# Especificación maestra del proyecto — POS gastronómico

**Versión:** 1.0  
**Estado:** documento de alcance para diseño, estimación, implementación y validación con el propietario del producto.  
**Fecha:** 28 de diciembre de 2026  
**Propietario del producto:** Luis Mariño.  
**Nombre de trabajo:** POS Gastronómico (nombre comercial pendiente).

> Este documento es la referencia funcional y técnica consolidada para el equipo de desarrollo. Sustituye como base de trabajo a la especificación v0.1 en lo que respecta a prioridades y arquitectura. No representa un sistema implementado ni probado. Las reglas identificadas como obligatorias deben cumplirse; las decisiones propuestas y pendientes se validarán con el propietario antes de cerrar el diseño.

## 1. Propósito y alcance

Construir un sistema original de punto de venta y gestión operacional para hamburgueserías, perros calientes, completos, food trucks, cafeterías y restaurantes de comida rápida. Debe cubrir el proceso desde la configuración del menú hasta el pedido, preparación, cobro, control de inventario y gestión administrativa.

El sistema deberá diseñarse desde el inicio como un producto multiempresa, multisucursal, multiusuario y multicaja, con potencial de comercialización como SaaS. Debe funcionar desde navegadores web y, cuando sea compatible, como PWA instalable en la pantalla de inicio. No debe exigir aplicaciones independientes ni distribución por App Store o Google Play.

### Objetivos

- Tomar pedidos rápidamente desde un teléfono de un garzón y desde una caja táctil.
- Enviar pedidos simultáneos a cocina caliente, fría, barra u otra estación configurable.
- Cobrar, imprimir, controlar caja, inventario, costos y reportar ventas con trazabilidad.
- Compartir un catálogo empresarial y permitir precios y disponibilidad por local.
- Garantizar aislamiento de datos entre empresas y restricciones de sucursal.
- Mantener una arquitectura modular, económica de operar y ampliable.
- Evitar dependencia de una plataforma comercial específica de facturación, pagos o delivery mediante adaptadores.
- Proteger datos, garantizar integridad transaccional y permitir restauración ante incidentes.

### Referencia funcional (no diseño)

- https://posfabim.cl/producto/software-punto-de-venta-comida-rapida/
- https://posfabim.cl/kit-food-1/
- https://posfabim.cl/producto/kit-punto-de-venta-food-2-impresoras-80mm-sin-iva/

Las publicaciones anuncian catálogo visual, pedidos móviles, impresión por estaciones, QR, mesas, multicaja/multiusuario, pago mixto, delivery, inventario y reportes. La oferta de equipamiento relacionada menciona clientes, proveedores, almacenes, permisos y otros registros administrativos; no se garantiza que todas esas funciones pertenezcan a una misma edición. No se ha probado la demo ni se dispone de acceso a su código fuente. Se utilizarán estas capacidades como benchmark funcional, sin copiar la interfaz, la marca, los textos comerciales, los diseños ni el código de terceros. Los requisitos propios adicionales se identifican en este documento.

## 2. Convenciones de alcance

- **P0:** necesario para la primera versión operativa; bloqueo de salida a producción si corresponde.
- **P1:** ampliación prevista después de estabilizar el núcleo.
- **P2:** evolución futura; no se debe implementar anticipadamente sin aprobación.
- **Obligatorio:** regla confirmada o condición fundamental de integridad y seguridad.
- **Propuesto:** decisión de diseño recomendada, no aprobada expresamente por el propietario.
- **Pendiente:** requiere definición del propietario, proveedor externo o validación técnica.
- Los IDs RF/RN/CA son referencias estables para issues, casos de prueba y trazabilidad.
- Todo requisito debe quedar trazado a una implementación y una evidencia de prueba. No inventar integraciones, credenciales, políticas comerciales ni datos reales.

## 3. Modelo organizacional y reglas obligatorias

### 3.1 Multiempresa (multi-tenant)

- Una plataforma permite registrar N empresas independientes.
- Cada empresa posee sus propias sucursales, usuarios autorizados, configuraciones, ventas, cajas, clientes, proveedores, inventarios y reportes.
- Cada empresa puede tener su propio nombre, identidad visual, moneda, zona horaria, parámetros comerciales y fiscales.
- La configuración inicial se orienta a Chile y CLP, con posibilidad de ampliar a otros mercados sin mezclar requisitos tributarios.
- No debe existir acceso a información de otra empresa mediante cambios de URL, IDs, filtros, WebSocket, endpoints, archivos, exportaciones ni búsquedas.
- Los administradores de una empresa no administran otras empresas. La eventual operación del SaaS debe tener permisos separados, acceso excepcional justificado y auditado, no acceso comercial indiscriminado.
- Se propone una base PostgreSQL compartida inicialmente, con company_id y restricciones compuestas; considerar políticas RLS como defensa adicional. No confiar exclusivamente en filtros de interfaz.

### 3.2 Multisucursal

- Una empresa puede tener una o múltiples sucursales, sin un límite artificial en el modelo de datos.
- Cada sucursal posee sus cajas, turnos, salones, mesas, impresoras, estaciones de cocina, almacenes, pedidos, stock y configuración operativa.
- El catálogo y recetas pueden ser de la empresa; habilitación, disponibilidad, precio y parámetros de venta pueden variar por sucursal.
- Todo movimiento operativo debe pertenecer inequívocamente a una empresa y una sucursal; los maestros compartidos deben mantener su alcance empresarial explícito.
- Se permite consultar consolidados de sucursales autorizadas en un módulo de supervisión con permiso específico. La consulta no concede acceso operativo adicional ni cambia la sucursal activa.
- No se puede mover un pedido abierto a otra sucursal como si fuese la misma mesa. Transferencia de inventario entre sucursales (P1/P2) requiere origen, destino, tránsito, recepción y auditoría.

### 3.3 Multiusuario y asignaciones

**Regla central confirmada por el propietario:** un usuario puede pertenecer a varias sucursales, pero no puede permanecer activo operativamente en dos sucursales al mismo tiempo. Debe cambiar de sucursal explícitamente.

- La identidad del usuario es única: no crear cuentas duplicadas para cada sucursal.
- Una identidad puede tener una o varias asignaciones autorizadas dentro de la empresa. La posibilidad de la misma identidad en múltiples empresas es una propuesta; debe aislarse por membresía empresarial y validarse.
- La pertenencia a una sucursal no implica pertenencia a todas las de la empresa.
- Una asignación conserva fechas de habilitación, estado y roles. Puede revocarse sin borrar historial.
- Un usuario puede tener uno o más roles según la sucursal (propuesto). Por ejemplo, cajero en Huechuraba y supervisor en Quilicura.
- El usuario puede operar únicamente en su sucursal activa. Una sucursal autorizada pero no activa no permite registrar pedidos, cobros, movimientos ni preparación.
- Varios usuarios diferentes deben poder operar de manera concurrente en la misma sucursal.
- Definir una única sucursal operativa activa por identidad (también si se habilita acceso a varias empresas); no solo por token o dispositivo.
- El permiso de consultar reportes agregados es independiente del contexto de escritura.
- Las credenciales deben ser personales. Prohibir usuarios compartidos para operaciones auditables.

#### Ejemplo ilustrativo

Pedro tiene autorización para S01 (cajero) y S02 (supervisor). Inicia sesión en S01 y registra pedidos. No podrá crear pedidos ni cobrar en S02 mientras su contexto operativo sea S01. Para operar S02 debe solicitar un cambio validado y, tras confirmarlo, el contexto S01 deja de ser válido. María puede continuar operando S01 simultáneamente.

### 3.4 Selección, cambio de sucursal y sesiones

Flujo obligatorio:

1. Autenticar al usuario e identificar la empresa o membresías habilitadas.
2. Mostrar únicamente las sucursales asignadas y activas de la empresa seleccionada; si hay una sola, permitir seleccionarla automáticamente según política.
3. Solicitar activación del contexto de sucursal. El servidor verifica asignación, rol, estado de empresa/local y restricciones operativas.
4. Si existe una sucursal activa diferente, no habilitar automáticamente dos contextos. Presentar el cambio al usuario con advertencia de sesiones anteriores y operaciones pendientes.
5. Validar cajas bajo responsabilidad del usuario, cobros en curso y otras operaciones críticas. Bloquear cambio si requieren cierre o traspaso autorizado. Los pedidos abiertos de un garzón pueden permanecer en el local y ser gestionados por otro usuario autorizado; registrar su autor original.
6. Actualizar el contexto en una transacción atómica con bloqueo o control de versión de la identidad. Dos cambios simultáneos jamás pueden habilitar dos sucursales.
7. Invalidar contextos y sesiones operativas de la sucursal anterior (incluidas conexiones WebSocket). Un dispositivo anterior debe solicitar selección nuevamente o cerrar sesión; jamás seguir escribiendo.
8. Cargar datos, permisos, caja y estaciones exclusivamente de la nueva sucursal. Eliminar o segregar caché del contexto anterior.
9. Auditar usuario, empresa, sucursal anterior/nueva, fecha/hora, dispositivo/sesión y resultado.

**Política propuesta:** permitir varias sesiones/dispositivos de una identidad en la misma sucursal; el cambio de sucursal revoca el contexto anterior en todos ellos. Pendiente de aprobación. Si se decide una sesión por usuario, se limitará además el número de dispositivos. Ninguna variante permite sucursales operativas simultáneas.

Diseño sugerido: registro user_operational_contexts con clave única user_id, company_id, branch_id, context_version y updated_at. Las sesiones guardan la versión de contexto. Cada operación valida la sesión, asignación y versión del contexto en el servidor. El cambio incrementa la versión y revoca sesiones anteriores. Para evitar carreras, cambios y escrituras críticas deben coordinarse dentro de transacciones con bloqueo compatible o mecanismo equivalente; no basta comprobar el token al principio de una petición.

Si un usuario se desactiva, pierde su asignación o su rol cambia, el servidor debe invalidar sesiones/permisos asociados. Deben existir expiración y revocación de sesiones, cierre de sesión manual y protección contra abuso.

### 3.5 Multiempresa con operación híbrida: condición de seguridad

No se puede garantizar simultáneamente cambio global de sucursal libre durante una partición de red y exclusividad estricta de sucursal sin coordinación. En primera versión se utilizará una autoridad única de contexto por implementación. En despliegue híbrido futuro se exigirá una autoridad central, concesiones de operación limitadas y controladas (leases/versiones), o una política de traspaso con confirmación verificable de que la autorización anterior quedó revocada. Una sucursal desconectada no debe seguir aceptando escrituras con una autorización que ya se considera revocada en otra. En ausencia de coordinación, bloquear cambio o limitar la operación al contexto válido hasta reconciliación. Definir el diseño exacto antes de habilitar multi-sucursal offline distribuido.

## 4. Actores, roles y permisos

RBAC con alcance de empresa y sucursal. Matriz de referencia, ajustable mediante permisos explícitos. Guardas en backend; ocultar botones no es una autorización.

| Rol | Alcance funcional propuesto |
|---|---|
| Administrador de plataforma | Alta/estado de empresas, soporte técnico restringido y auditado |
| Administrador de empresa | Sucursales, usuarios, roles, maestros, ajustes, reportes autorizados |
| Gerente/supervisor | Supervisar local, reportes, aprobar descuentos/anulaciones y cierres según permiso |
| Cajero | Abrir caja, registrar órdenes, cobrar, precuenta, imprimir, cerrar caja propia/asignada |
| Garzón | Consultar mesas, registrar y agregar líneas de pedido, enviar cocina, solicitar cuenta |
| Cocina/barra | Visualizar estación asignada, actualizar preparación, gestionar incidencias |
| Bodega | Insumos, recepciones, conteos, mermas y movimientos según autorización |
| Despacho | Preparar salida de pedidos, entrega y estados de delivery (P1) |
| Consulta/auditor | Lectura de datos autorizados, sin modificación |
| Cliente público | Carta QR y, si se habilita, autopedido limitado; nunca administración |

Permisos atómicos sugeridos: company.manage, branch.manage, users.assign, roles.manage, branch.switch, catalog.read/write, orders.create/edit/submit/cancel, orders.discount.approve, tables.manage, kitchen.read/update, cash.open/close/transfer, cash.movement.create, payments.record/refund, receipts.print/reprint, inventory.read/move/adjust, purchases.manage, reports.branch.read, reports.consolidated.read, fiscal.issue/retry, audit.read. Aplicar denegación por defecto y mínimo privilegio.

## 5. Módulos funcionales y especificaciones

### 5.1 Configuración y maestros

- Alta/edición/desactivación de empresas y sucursales; códigos únicos dentro del ámbito correcto.
- Configuración: zona horaria IANA, moneda, precisión/formatos, horarios, medios de pago, impresoras, estaciones, numeración y parámetros autorizados.
- Sucursales pueden habilitar/deshabilitar mesas, delivery, retiro, gestión de stock y carta QR según alcance.
- Categorías, productos, fotografías optimizadas, descripción, SKU, código de barras opcional, atributos, marcas, precio y estado.
- Tipos: producto preparado, insumo, producto de reventa, combo. Distinguir artículos vendibles y consumibles.
- Variantes (tamaño, simple/doble), modificadores (extra queso, sin cebolla, cambio de salsa), grupos con mínimo/máximo de selecciones, cantidad, precio adicional y consumo adicional/reducido.
- Combos con componentes obligatorios/opcionales y selecciones limitadas; calcular precio en backend.
- Precios por sucursal y fechas de vigencia, moneda y reglas de redondeo. No modificar retroactivamente ventas históricas.
- Deshabilitar producto sin borrar historial; producto no disponible no se vende salvo política explícita.
- Recursos visuales propios o licenciados; no extraer recursos del competidor.

### 5.2 Punto de venta y pedidos (POS)

La pantalla de caja debe funcionar con ratón y pantalla táctil, catálogo visual, búsqueda, categorías, carrito, cantidades, instrucciones, descuentos y total destacado. Adaptarse a tamaño de pantalla y velocidad de atención.

Canales:
- Mostrador/consumo directo.
- Mesa/salón.
- Para llevar (retiro).
- Delivery: identificación del canal P0; operación completa P1.

Flujo:
1. Seleccionar canal y mesa/cliente cuando corresponda.
2. Agregar productos, combos, extras, variantes, notas y cantidades.
3. Backend valida disponibilidad, permisos y precios, recalcula importes y retorna total.
4. Guardar borrador o confirmar pedido, asignando identificador y número visible según sucursal.
5. Confirmación persiste pedido y líneas, historial y eventos de cocina/stock definidos antes de avisar al cliente.
6. Enviar nuevas líneas a las estaciones correspondientes; no reenviar líneas ya confirmadas salvo reimpresión autorizada.
7. Preparar, entregar y cobrar según modalidad (prepago o postpago).
8. Emitir comprobante interno y documento tributario cuando corresponda.
9. Cerrar pedido cuando se satisfagan las condiciones de cobro y entrega definidas.

Reglas:
- Un borrador no se imprime ni consume inventario automáticamente.
- El estado de preparación y el estado financiero son independientes. Un pedido pagado puede estar pendiente de preparación.
- Cada línea conserva precio, descuentos, impuestos aplicables, modificadores, receta/versiones, moneda y descripción relevantes al momento de venta.
- La modificación después de envío produce un evento diferenciado; no sobrescribir una comanda histórica.
- La anulación total/parcial exige motivo, permiso y auditoría. Si existe cobro, utilizar flujo de devolución/reversa, no eliminar venta.
- Precios y cálculos monetarios solo son definitivos en backend.
- Cada solicitud de confirmación/cobro/reversa recibe una clave de idempotencia con ámbito adecuado. Reintentar devuelve el resultado previo o conflicto si cambió el contenido.
- Concurrencia sobre pedido: versión/optimistic locking o estrategia transaccional definida; evitar pérdida silenciosa de cambios entre dispositivos.
- Promociones y descuentos P1: vigencia, reglas de acumulación, ámbito por sucursal, aprobación, importe máximo (parámetro), historial.

### 5.3 Garzón móvil

- PWA optimizada para teléfonos iPhone/Android en orientación vertical, operable con una mano y controles táctiles grandes.
- Inicio muestra sucursal activa, sesión, salones, mesas asignadas y pedidos en curso.
- Selección rápida de mesa, carga de productos, modificaciones y notas (sin cebolla, extra queso, etc.).
- Enviar pedido a cocina y recibir confirmación del servidor; distinguir claramente borrador, pendiente de envío y confirmado.
- Agregar nuevas líneas a mesa abierta sin duplicar anteriores.
- Consultar estados por línea/pedido y avisos de pedido listo; ante desconexión, mostrar estado y resincronizar.
- Solicitar precuenta/atención de caja; el cobro por garzón solo si tiene permiso.
- No permitir cambiar precio, anular líneas confirmadas o consultar otras sucursales sin autorización apropiada.
- No requiere comprar un dispositivo especial ni instalar app nativa para funcionar dentro de la red compatible.

### 5.4 Mesas y salones

- Crear, editar, habilitar/deshabilitar salones, terrazas y mesas sin límite funcional fijo.
- Nombre/número de mesa único por salón, capacidad opcional, estado y garzón asignado.
- Estados de presentación sugeridos: libre, ocupada, por cobrar, fuera de servicio. Derivarlos de pedidos y estado administrativo, no mantener flags contradictorios.
- Una mesa puede tener una cuenta activa según política de MVP; grupos/cuentas múltiples y división de cuenta P1.
- Transferir mesa, unir mesas, dividir cuenta y reasignar garzón P1; sin perder pedidos, líneas o historial.
- No liberar automáticamente una mesa con saldo pendiente, salvo cierre autorizado conforme a una regla definida.
- No transferir mesas entre sucursales.

### 5.5 Cocina (KDS) y comandas

- Estaciones configurables por sucursal: cocina caliente, cocina fría, plancha, frituras, barra, empaque u otras.
- Producto/grupo de productos tiene regla de enrutamiento; combos distribuyen sus componentes según estación.
- El KDS recibe eventos confirmados en tiempo real y permite recuperar el estado real tras reconectar.
- Mostrar número pedido, mesa/canal, productos, cantidades, variantes, notas, hora, tiempo transcurrido y prioridad.
- Estado por tarea/línea: pendiente, preparando, listo, cancelado. Registrar entrega/despacho en el flujo de servicio.
- El cocinero actualiza solo estaciones autorizadas; supervisor puede reasignar/revertir estados con motivo.
- Pedido listo cuando todas las tareas requeridas vigentes están listas; entrega depende del proceso de servicio.
- Si se agrega una línea después de estar listo, recalcular estado sin destruir historial.
- Alertas visuales de demora y pantalla pública con número de retiro (P1); evitar exponer nombres/teléfonos al público.
- Impresión de comandas por estación configurable; mostrar adición, modificación, cancelación y copia en su caso.
- Si falla impresión, conservar pedido y trabajo de impresión, alertar y reintentar controladamente. Si es ambiguo que ya imprimió, ofrecer reimpresión marcada. No afirmar entrega física exactamente una vez.
- KDS y comandas impresas pueden utilizarse juntos o por configuración.

### 5.6 Caja, pagos y propinas

Entidades distintas: caja física/lógica, terminal, sesión de caja (turno), pedido, venta, pago, devolución y movimiento de caja.

Apertura:
- Seleccionar caja habilitada de sucursal activa. Registrar responsable, fecha, monto inicial y moneda.
- Prohibir dos sesiones abiertas para la misma caja salvo política explícita de caja compartida; distintos cajeros pueden utilizar cajas diferentes.
- Definir caja compartida y transferencia P1 o requisito adicional si el negocio lo exige.

Cobros:
- Registrar efectivo, tarjeta y transferencia; opcional otros medios parametrizados.
- Pagos mixtos: permitir múltiples pagos, validar sumatoria, no superar el importe por cobrar salvo efectivo entregado que genera vuelto. Distinguir monto aplicado, monto recibido y vuelto.
- Permitir pagos parciales solo según política aprobada; propuesta: pedido queda PENDIENTE/PARCIAL hasta completar.
- La propina sugerida (referencia 10%) debe ser configurable, voluntaria y mostrarse separadamente antes de aceptar el pago; no tratarla automáticamente como venta. Validar cálculo y tratamiento fiscal/contable antes de producción.
- Precuenta es informativa y no equivale a documento tributario.
- Descuentos, devolución total/parcial, cambio de forma de pago y reversa requieren permisos, motivo y registro; validar proceso fiscal y de pagos externos.
- Reintentos de cobro no pueden duplicar pagos. Para terminal integrada, esperar confirmación verificable, manejar resultado desconocido y reconciliar; registrar medio de pago manual no prueba autorización bancaria.
- No almacenar CVV ni datos completos de tarjetas. Usar identificadores/referencias permitidos del proveedor.

Movimientos:
- Registrar ingresos/egresos ajenos a venta con categoría, motivo, monto, usuario y turno.
- Registro de pagos a proveedor y empleado en alcance posterior; no confundir con una nómina legal integrada.
- Cierre: fondo inicial + cobros netos en efectivo + ingresos - egresos - devoluciones en efectivo = efectivo esperado; tratamiento separado de propinas/cambios según la política de caja. Comparar con efectivo contado y registrar diferencia.
- Reportar otros medios por separado y conciliación externa; un cobro de tarjeta no aumenta efectivo.
- Cierre inmutable: correcciones mediante movimientos compensatorios autorizados, nunca editando cierres históricos.
- Impedir operaciones contra turno cerrado; supervisión de cajas abiertas y cerradas por local.

### 5.7 Inventario, recetas y costos

Modelo:
- Almacenes por sucursal y ubicaciones opcionales.
- Unidad base por artículo (unidad, gramos, ml, etc.) y equivalencias explícitas. No permitir conversiones dimensionalmente inválidas.
- Ingredientes, productos de reventa, empaques, recetas versionadas y rendimiento de preparación.
- Recetas con cantidad base, merma/rendimiento cuando proceda, variantes, extras y sustituciones que impactan consumo.
- Ejemplo ficticio: hamburguesa doble = 1 pan + 2 carnes + 2 láminas queso + 30 g tomate. Extra queso agrega consumo. Sin tomate reduce consumo si efectivamente no se prepara con tomate.
- Stock por almacén y cantidad; movimientos de entrada/salida, consumo, ajuste, merma, devolución y transferencia, con referencia al origen.
- Libro de movimientos auditable; saldo derivado o materializado con consistencia transaccional. Nunca actualizar existencias sin movimiento.
- Conteos físicos, diferencias y aprobaciones; motivo obligatorio en ajuste.
- Stock mínimo/máximo y alertas; disponibilidad de producto según stock y disponibilidad operativa.
- Propuesta de política: reservar al confirmar pedido y consumir al iniciar preparación o en el evento acordado; liberar reserva por anulación previa. Si ya se utilizó materia prima, registrar merma/no restaurar automáticamente. El evento definitivo de consumo y política de reservas quedan pendientes de aprobación.
- Evitar doble consumo con clave de unicidad y registro del evento de origen.
- Stock negativo: bloquear o permitir con excepción autorizada según política pendiente; nunca ocultarlo. Controlar concurrencia de consumo.
- Costeo: promedio ponderado como candidato, alternativa FIFO a evaluar. Guardar costo de venta/receta con fecha y versión; no recalcular márgenes históricos usando costo actual.
- Costo de producto, costo de extras, costo de combo, margen bruto y rendimiento; fórmulas y costos incluidos definidos antes de reportar rentabilidad.

### 5.8 Compras y proveedores (P1)

- Maestro proveedor empresarial, contactos, identificadores, estado, condiciones de compra.
- Registro de compra, recepciones parciales, líneas, unidades, cantidades, precio y documento de referencia.
- Recepción confirmada genera movimientos de entrada y cálculo de costo según política; impedir dobles recepciones.
- Registro de pagos, saldos y devoluciones a proveedor sin pretender sustituir un ERP contable completo.
- Reportes de compras, historial de precios, stock y proveedores.
- Vincular cada recepción/pago con sucursal autorizada y almacén válido.

### 5.9 Clientes, delivery y carta QR

- Cliente opcional para venta de mostrador; datos necesarios únicamente. Cliente empresarial con visibilidad regulada por roles.
- Historial de compras y direcciones; no mostrar datos privados a cocina salvo instrucción necesaria.
- Delivery P1: canal, dirección, contacto, costo de despacho, notas, responsable/despachador y estados pendiente, preparando, listo, en despacho, entregado, cancelado.
- Reconciliar costo y cobro; no sugerir integración automática con apps externas sin contar con contratos/API.
- Carta QR P1: URL pública asociada a empresa/sucursal, menú, imágenes, precios y disponibilidad actualizados; no expone endpoints de administración.
- Autopedido público, seguimiento y pago en línea P2: protección contra spam, expiración, validación server-side y aceptación por restaurante.
- Integración con plataformas externas de delivery P2 mediante adaptadores e idempotencia.

### 5.10 Reportería y administración

- Dashboard por sucursal, fechas/turno y permisos; consolidado empresarial con autorización desde P0 en su forma básica.
- Ventas por día, semana, mes, período, producto, categoría, vendedor, canal, forma de pago, caja y sucursal.
- Mostrar ventas brutas, descuentos, devoluciones, netas, impuestos cuando definidos, propinas y despacho separadamente.
- Ticket promedio: ventas netas elegibles / cantidad de tickets elegibles; acordar exclusiones y tratamiento de anulaciones.
- Cierres, diferencias de caja, ingresos/egresos, inventario, mermas, compras y stock.
- P1: costos/margen bruto, tendencia, horas punta, productos más vendidos, promedio de preparación y alertas.
- Exportación CSV/Excel/PDF P1; respetar filtros, autorizaciones, zona horaria y datos enmascarados. CSV con protección frente a fórmulas dañinas.
- Definir día comercial para turnos que cruzan medianoche; conservar timestamps UTC y convertir a zona de sucursal.
- Reportes deben cuadrar con transacciones y no interpretar cobros parciales como ventas duplicadas.

### 5.11 Facturación electrónica y Chile

- Separar pedido, venta registrada, comprobante/precuenta y documento tributario.
- Abstraer proveedor fiscal mediante interfaz; implementar adaptador validado para boleta/factura y documentos de corrección requeridos.
- Verificar requisitos vigentes del SII, proceso de autorización, certificación, formato, folios y emisión antes de producción; no se fijan requisitos legales completos en este documento ni se declara cumplimiento.
- Configurar datos fiscales por empresa y sucursal según corresponda, credenciales en almacenamiento seguro, ambiente de prueba/producción separado.
- Estados fiscales: no requerido, pendiente, enviado, aceptado/rechazado según proveedor y resultado real. Guardar correlación, identificador, evidencia y estado. No marcar aceptado sin confirmación.
- Reintento, reconciliación y corrección sin duplicar documentos; manejar caídas del proveedor según procedimiento fiscal validado.
- Los comprobantes internos nunca deben presentarse como boletas electrónicas válidas.
- Integración fiscal P0 como bloqueo antes de producción fiscal cuando corresponda; proveedor y alcance pendientes.
- Pagos electrónicos integrados son independientes de boleta; validar con proveedor el flujo y contingencias.

### 5.12 Impresión, dispositivos y configuración

- Impresoras térmicas 58/80 mm; preferencia 80 mm en cocina y caja, por validar modelos.
- Enrutamiento por sucursal y estación, múltiples impresoras, formatos configurables, marca propia.
- Impresora local USB o red, compatibilidad ESC/POS por comprobar. Gaveta electrónica y lector códigos de barras opcionales.
- Comanda, precuenta, comprobante interno, cierre de caja y documentos permitidos.
- Agente de impresión local autenticado y limitado a equipos autorizados, o mecanismo equivalente. No exponer puertos de impresora a Internet ni usar impresión silenciosa de navegador suponiendo soporte universal.
- Cola persistente de trabajos: pending, processing, sent, failed, uncertain, cancelled; registrar intentos y razón de fallo. Reimpresión requiere permiso y deja evidencia.
- Agente no debe poder acceder a toda la base; recibir solo los trabajos necesarios de su local.

## 6. Estados y reglas de transición

Estados de referencia, a cerrar en diseño detallado; no mezclar estados financieros, preparación y ciclo de pedido.

| Objeto | Estados propuestos | Regla |
|---|---|---|
| Pedido | draft, confirmed, closed, cancelled | Cierre sujeto a pago/entrega según canal |
| Preparación por tarea | pending, preparing, ready, cancelled | Solo estación/rol autorizado; historial |
| Servicio/entrega | pending, delivered, cancelled | Mesa, retiro o despacho |
| Pago del pedido | unpaid, partial, paid, refunded/partially_refunded | Derivado de cobros y reversas confirmados |
| Sesión caja | open, closing, closed | Cierre exige arqueo, no admitir pagos al cierre |
| Sesión usuario | active, revoked, expired | Vinculada a la versión de contexto |
| Documento fiscal | not_required, pending, sent, accepted, rejected, unknown | Según respuesta validada |
| Movimiento inventario | posted, reversed (referencia compensatoria) | No borrado histórico |
| Despacho | pending, preparing, ready, out_for_delivery, delivered, cancelled | P1 |
| Trabajo impresión | pending, processing, sent, failed, uncertain, cancelled | Reintentos trazables |

Toda transición se controla en backend con permiso, estado previo, control de concurrencia, idempotencia cuando corresponda y auditoría. No aceptar transición arbitraria enviada por cliente.

## 7. Backlog consolidado de requisitos

Se mantienen los IDs 001–039 para continuidad. Los nuevos requisitos 040+ precisan reglas organizacionales. P0/P1/P2 son propuestas de entrega, excepto requisitos obligatorios de multiempresa/multisucursal/multiusuario desde el núcleo.

| ID | Requisito | Prioridad |
|---|---|---|
| RF-001 | Catálogo visual y disponibilidad por local | P0 |
| RF-002 | Venta mostrador, mesa, retiro, canal delivery | P0 |
| RF-003 | Búsqueda, cantidades, extras, variantes y notas | P0 |
| RF-004 | Combos y selección de componentes | P0 |
| RF-005 | Promociones/descuentos autorizados | P1 |
| RF-006 | Cancelación/devolución trazable | P0 |
| RF-007 | Pedidos desde móvil/tablet | P0 |
| RF-008 | Agregar líneas, consultar estados, notificaciones cocina | P0 |
| RF-009 | Enrutamiento por estación | P0 |
| RF-010 | Impresión comanda/precuenta 58/80 mm | P0 |
| RF-011 | Pantalla KDS y tiempos | P0 |
| RF-012 | Pantalla de turnos y alertas de demora | P1 |
| RF-013 | Salones y mesas configurables | P0 |
| RF-014 | Unión, transferencia, división de cuentas y asignación avanzada | P1 |
| RF-015 | Múltiples cajas y turnos | P0 |
| RF-016 | Arqueo, ingresos/egresos y diferencias | P0 |
| RF-017 | Efectivo/tarjeta/transferencia, pagos mixtos | P0 |
| RF-018 | Precuenta y propina voluntaria separada | P0 |
| RF-019 | Inventario por almacén y movimientos | P0 |
| RF-020 | Recetas, rendimiento y unidades | P0 |
| RF-021 | Consumo/reversa trazable e idempotente | P0 |
| RF-022 | Mínimos/máximos, alertas, mermas y costos | P1 (movimientos de merma básicos P0) |
| RF-023 | Proveedores, compras, recepciones y pagos | P1 |
| RF-024 | Clientes, historial y direcciones | P1 |
| RF-025 | Delivery, despacho y costos | P1 |
| RF-026 | Carta QR por sucursal | P1 |
| RF-027 | Autopedido y seguimiento cliente | P2 |
| RF-028 | Multiusuario, usuarios, roles y permisos | P0 |
| RF-029 | Auditoría de acciones sensibles | P0 |
| RF-030 | Reportes por período | P0 |
| RF-031 | Ventas por producto/vendedor/categoría/canal/medio | P0 |
| RF-032 | Indicadores de margen, tiempos y mermas | P1 |
| RF-033 | Exportaciones y supervisión ampliada | P1 |
| RF-034 | Documentos tributarios/integración SII validada | P0 antes de producción fiscal |
| RF-035 | Tickets configurables, impresión local y gaveta compatible | P0 (gaveta si se usa) |
| RF-036 | Códigos de barras, atributos y marcas | P1 |
| RF-037 | Multisucursal, aislamiento y vistas autorizadas | P0 (antes P2; actualizado) |
| RF-038 | Integraciones terminal/pasarela/delivery | P2, salvo necesidad de lanzamiento |
| RF-039 | Registro de pagos a empleados | P2 |
| RF-040 | Multiempresa, aislamiento de tenants | P0 |
| RF-041 | Una identidad con asignaciones a múltiples sucursales | P0 |
| RF-042 | Roles/permisos por asignación de sucursal | P0 |
| RF-043 | Un único contexto operativo activo por usuario | P0 |
| RF-044 | Cambio explícito, atómico y auditado de sucursal | P0 |
| RF-045 | Revocación de sesiones/contextos viejos y WebSocket | P0 |
| RF-046 | Bloqueo de cambio por caja/cobro crítico pendiente; traspaso controlado | P0 |
| RF-047 | Permiso separado de lectura consolidada | P0 |
| RF-048 | PWA responsive en iOS, Android y escritorio | P0 |
| RF-049 | Comunicación en tiempo real y recuperación de eventos | P0 |
| RF-050 | Gestión de desconexiones, estado visible, reintentos seguros | P0 |
| RF-051 | Administración de precios/disponibilidad por sucursal | P0 |
| RF-052 | Sincronización distribuida cloud/local con exclusividad de contexto | P2, no habilitar sin diseño probado |
| RF-053 | Transferencia de stock entre locales | P1 |
| RF-054 | Copias de seguridad y restauración probada | P0 |
| RF-055 | Administración remota segura bajo permisos autorizados | P1 |
| RF-056 | Gestión explícita de impresión incierta/reintentos | P0 |

## 8. Arquitectura técnica propuesta

**Patrón:** monolito modular orientado a API, con principios de arquitectura hexagonal y DDD pragmático. Un backend desplegable; módulos por dominio y adaptadores externos separados. Evitar microservicios, Kubernetes y Kafka inicialmente.

**Stack recomendado (pendiente de fijar versiones estables/LTS compatibles):**

| Capa | Elección |
|---|---|
| Backend | Rust + Axum + Tokio |
| Acceso a datos | SQLx y migraciones SQL |
| Base | PostgreSQL |
| Frontend | React + TypeScript + Vite |
| UI | shadcn/ui + Tailwind CSS o componentes propios accesibles |
| Multiplataforma | PWA (manifest, service worker cuando aplique) |
| Cliente local | IndexedDB para borradores/cola limitada, no fuente contable de verdad |
| API | REST JSON, OpenAPI, WebSocket para eventos |
| Validación y serialización | serde y validadores apropiados |
| Proxy | Caddy (HTTPS, proxy API) |
| Despliegue | Docker Compose |
| Control de versiones | Git, monorepo |
| CI/CD | GitHub Actions o equivalente aprobado |
| Impresión | Agente local autenticado, adaptador ESC/POS/red |
| Observabilidad | Logs estructurados, trazas/correlación, métricas y alertas |
| Pruebas | Rust unit/integration, PostgreSQL real en CI, Playwright/E2E u otro equivalente |

### 8.1 Vista de componentes

```mermaid
flowchart TD
    W[Garzón móvil PWA] --> H[HTTPS / Caddy]
    P[POS caja PWA] --> H
    K[KDS cocina PWA] --> H
    A[Administración PWA] --> H
    H --> F[Frontend web]
    H --> B[Backend Rust + Axum]
    B --> DB[(PostgreSQL)]
    B --> Q[Worker de eventos y tareas]
    Q --> DB
    Q --> PA[Agente impresión autenticado]
    PA --> PR[Impresoras de estación y caja]
    Q --> EXT[Adaptadores SII / pagos / delivery]
    B -. WebSocket .-> H
```

El frontend y la API pueden servirse bajo el mismo origen para simplificar sesiones; separar rutas /api y /ws. Worker puede ser parte del mismo ejecutable inicialmente o proceso del mismo código. PostgreSQL conserva el estado definitivo. No implementar sincronización bidireccional ni duplicar bases por sucursal sin diseño específico.

### 8.2 Capas por módulo

- Presentación: HTTP handlers, DTO, validación de entrada, autenticación de transporte, conexión WebSocket.
- Aplicación: casos de uso, autorización contextual, transacciones, orquestación, publicación de eventos persistentes.
- Dominio: entidades, objetos de valor, estados, invariantes, políticas de cálculo, contratos de repositorio y eventos.
- Infraestructura: SQLx, PostgreSQL, adaptadores de impresión, pagos, fiscal, almacenamiento, tareas.
- Las dependencias de dominio no importan HTTP, SQLx ni proveedores externos. No sobreingenierizar módulos CRUD simples.
- Los módulos interactúan mediante contratos/casos de uso y eventos; no manipular directamente tablas ajenas sin acuerdos de integridad.
- Transacción única cuando una operación debe guardar venta/pago/movimiento/evento en conjunto. Comunicación con terceros mediante tareas persistentes y compensación/reconciliación, no una transacción distribuida ficticia.

### 8.3 Estructura propuesta de repositorio

```text
gastronomy-pos/
  backend/
    Cargo.toml
    src/
      main.rs
      modules/
        identity/           # empresas, usuarios, asignaciones y contexto
        catalog/            # productos, variantes, combos, precios
        orders/
        dining/             # salones, mesas, servicio
        kitchen/
        cash/
        payments/
        inventory/
        purchasing/
        customer/
        delivery/
        digital_menu/
        reporting/
        fiscal/
        printing/
        audit/
      shared/               # errores, IDs, dinero, tiempo, outbox
    migrations/
    tests/
  frontend/
    package.json
    src/
      features/
      components/
      layouts/
      services/
      routes/
      pwa/
    tests/
  printing-agent/
  infrastructure/
    compose/
    backups/
  docs/
    requirements/
    architecture/
    adr/
    api/
    runbooks/
  compose.yaml
  .env.example
  README.md
```

No crear repositorios separados ni dependencias prematuras. No introducir secretos en .env.example, contenedores ni Git.

### 8.4 API y eventos (contrato candidato)

Usar /api/v1, representación JSON, códigos HTTP coherentes, paginación, filtros, errores estables y correlation_id. Las rutas son ejemplos de diseño; documentar contrato definitivo OpenAPI antes de consolidar consumidores.

| Método/ruta | Función |
|---|---|
| POST /api/v1/auth/login | Autenticación |
| GET /api/v1/me | Identidad y contexto actual |
| GET /api/v1/me/branches | Asignaciones habilitadas |
| POST /api/v1/me/active-branch | Seleccionar/cambiar sucursal |
| POST /api/v1/auth/logout | Revocar sesión |
| GET /api/v1/catalog/products | Catálogo según contexto |
| POST /api/v1/orders | Crear borrador |
| POST /api/v1/orders/{id}/confirm | Confirmar idempotentemente |
| POST /api/v1/orders/{id}/lines | Agregar líneas |
| POST /api/v1/orders/{id}/cancel | Cancelación autorizada |
| GET /api/v1/kitchen/tasks | Estado de estación |
| POST /api/v1/kitchen/tasks/{id}/transition | Preparación |
| POST /api/v1/cash-sessions/open | Abrir turno |
| POST /api/v1/orders/{id}/payments | Registrar cobro |
| POST /api/v1/payments/{id}/refund | Reversa/devolución |
| POST /api/v1/cash-sessions/{id}/close | Cierre |
| POST /api/v1/inventory/movements | Movimiento autorizado |
| GET /api/v1/reports/sales | Reportes en alcance |
| GET /api/v1/events?after=... | Recuperación/resincronización según diseño |
| WS /ws | Eventos autenticados por contexto/estación |

- No aceptar company_id/branch_id de cliente sin verificar autorización y contexto. Para operación tomar el contexto activo de servidor; endpoints administrativos deben autorizar el alcance solicitado separadamente.
- Errores propuestos: INVALID_CONTEXT, BRANCH_NOT_AUTHORIZED, BRANCH_SWITCH_BLOCKED, SESSION_REVOKED, VERSION_CONFLICT, IDEMPOTENCY_CONFLICT, INSUFFICIENT_STOCK, CASH_SESSION_CLOSED, PAYMENT_UNKNOWN. Respuesta con código, mensaje seguro, correlation_id y detalles permitidos.
- Eventos de referencia: order.confirmed, order.lines_added, order.cancelled, kitchen.task_updated, order.ready, payment.recorded, cash.closed, inventory.moved, print.job_failed, user.branch_changed.
- Evento lleva event_id, company_id, branch_id, aggregate_id, version, occurred_at y payload mínimo permitido.
- Persistir outbox en la misma transacción que el cambio para recuperar publicaciones tras fallo. Worker procesa con reintentos acotados, backoff y deduplicación por event_id; controlar orden por agregado cuando sea crítico.
- WebSocket no es registro definitivo. En desconexión, recuperar vista/cursores del servidor; suscripción valida sesión y contexto, se revoca ante cambio.
- No transportar secretos, datos completos de pago o datos privados innecesarios en eventos.

### 8.5 Flujo de pedido y eventos

```mermaid
sequenceDiagram
    participant G as Garzón/POS
    participant B as API Rust
    participant D as PostgreSQL
    participant W as Worker/eventos
    participant K as Cocina KDS
    G->>B: Confirmar pedido (Idempotency-Key)
    B->>B: Validar contexto, permisos, precios y versión
    B->>D: Guardar pedido + tareas + outbox en transacción
    D-->>B: Commit
    B-->>G: Pedido confirmado
    W->>D: Leer evento pendiente
    W-->>K: Notificar pedido por estación
    K->>B: Marcar tarea lista
    B->>D: Guardar estado + evento
    B-->>W: Evento disponible
    W-->>G: Pedido listo / actualizar vista
```

### 8.6 Modelo de datos conceptual

Identificadores internos UUID como propuesta; número legible de pedido por sucursal y ámbito temporal definido con restricción única. IDs globalmente únicos no sustituyen validación de tenant. Las tablas deben incluir timestamps, claves foráneas, restricciones de unicidad y estado cuando corresponda.

| Entidad/tabla candidata | Relaciones y campos clave |
|---|---|
| companies | id, code, name, status, configuración |
| branches | id, company_id, code, name, timezone, status |
| users | id, login único según política, credential_hash, status |
| company_memberships | user_id, company_id, status |
| user_branches | id, user_id, company_id, branch_id, status |
| roles / permissions | código, alcance empresarial/global predefinido |
| role_permissions / user_branch_roles | role_id, permission_id / assignment_id, role_id |
| user_operational_contexts | user_id único, company_id, branch_id, version, estado |
| sessions | id, user_id, context_version, expiración/revocación, device info mínima |
| areas / tables | company_id, branch_id, área, código, estado |
| categories / products | company_id, SKU, tipo, nombre, estado |
| product_branch_settings | company_id, branch_id, product_id, availability, price/version |
| modifier_groups / modifiers / product_modifiers | reglas, precio, cantidad, consumo |
| combos / combo_components | empresa, producto, componentes y opciones |
| units / unit_conversions | unidad base, equivalencias válidas |
| recipes / recipe_versions / recipe_items | producto, versión, ingrediente, cantidades, rendimiento |
| warehouses / stock_balances | company_id, branch_id, producto/insumo y almacén |
| inventory_movements / reservations | ámbito, cantidad, tipo, origin_id, fecha, idempotencia |
| suppliers / purchase_orders / purchase_receipts / supplier_payments | empresa/local, referencias, importes y estados |
| customers / customer_addresses | empresa, datos necesarios, permisos |
| orders | company_id, branch_id, número, canal, mesa, creador, estado, version |
| order_items / order_item_modifiers | order_id, product_id, snapshot de precio/costo/receta/nota |
| kitchen_stations / kitchen_tasks | sucursal, estación, línea de pedido, estado |
| cash_registers / cash_sessions | local, caja, responsable, apertura/cierre y totales |
| cash_movements | sesión, tipo, monto, referencia, usuario |
| payments / refunds / tips | pedido/venta, sesión, método, monto, estado, referencia |
| sales / sale_items | registro financiero y snapshots trazables según diseño |
| fiscal_documents | venta, tipo, estado, referencia proveedor, correlation_id |
| delivery_orders | order_id, datos despacho, costo, estado |
| printers / print_jobs | local, estación, tipo, destino, intentos, estado |
| audit_events | actor, empresa/local, acción, objeto, timestamp, motivo, cambios mínimos |
| outbox_events / processed_events | evento, versión, estado, intento, consumidor |
| idempotency_records | ámbito, clave, hash del contenido, resultado, expiración según política |

Asegurar FKs compuestas o validación equivalente para impedir relaciones entre empresas/sucursales incompatibles. Usar cantidades DECIMAL/NUMERIC; dinero en unidades menores enteras o DECIMAL con precisión documentada y reglas de redondeo (nunca float binario). Guardar UTC, aplicar timezone del local. Índices por tenant, sucursal, fecha, estado y claves de consulta. No eliminar físicamente transacciones financieras/operativas históricas; usar estados y contrapartidas. Retención y supresión de datos personales según requisitos aplicables.

```mermaid
erDiagram
    COMPANY ||--o{ BRANCH : posee
    COMPANY ||--o{ MEMBERSHIP : autoriza
    USER ||--o{ MEMBERSHIP : pertenece
    BRANCH ||--o{ USER_BRANCH : asigna
    USER ||--o{ USER_BRANCH : tiene
    USER_BRANCH ||--o{ ASSIGNMENT_ROLE : concede
    ROLE ||--o{ ASSIGNMENT_ROLE : define
    USER ||--o| ACTIVE_CONTEXT : controla
    BRANCH ||--o{ ACTIVE_CONTEXT : contextualiza
    USER ||--o{ SESSION : autentica
    BRANCH ||--o{ CASH_REGISTER : tiene
    CASH_REGISTER ||--o{ CASH_SESSION : abre
    BRANCH ||--o{ ORDER : recibe
    ORDER ||--|{ ORDER_ITEM : contiene
    ORDER_ITEM ||--o{ KITCHEN_TASK : genera
    ORDER ||--o{ PAYMENT : recibe
    CASH_SESSION ||--o{ PAYMENT : registra
    BRANCH ||--o{ WAREHOUSE : posee
    WAREHOUSE ||--o{ INVENTORY_MOVEMENT : registra
```

ER conceptual parcial; no es DDL final.

## 9. Despliegue, conectividad y PWA

### 9.1 Opciones

- Local: un servidor (mini PC o equipo Linux), red cableada/Wi-Fi, dispositivos web, impresoras. Si cae Internet pero servidor y red local funcionan, las operaciones internas pueden continuar. Servicios SII/pagos/delivery externos pueden no estar disponibles.
- Nube: VPS/infraestructura central, HTTPS, datos centralizados y acceso remoto; depende de Internet para confirmar operaciones si no se implementa contingencia específica.
- Híbrido (objetivo futuro): operación local por sucursal y sincronización con autoridad central. Requiere diseño de consistencia, identidad, autorización, conflictos, idempotencia, reconciliación y recuperación. No implementar en MVP simultáneamente con dos autoridades de datos.

**Propuesta MVP:** elegir un único despliegue autoritativo por instalación (local para piloto de un local si se exige continuidad de Internet, nube si el objetivo es varias sucursales conectadas). Multiempresa y multisucursal soportados en el dominio desde primera versión, con un backend centralizado por instalación. Selección definitiva pendiente del propietario.

### 9.2 PWA

- HTTPS válido y manifest; service worker para caché de recursos estáticos, instalación cuando soporte navegador.
- No depender de una tienda de aplicaciones; probar el flujo de agregar al inicio en iPhone/Android y Windows/macOS.
- Offline no equivale a sincronización automática: permitir borradores en IndexedDB claramente marcados no enviados, o definir explícitamente que no se puede confirmar sin servidor.
- Una vez recuperada red, reenviar con mismo ID/clave de idempotencia y verificar contexto, precios y disponibilidad. Resolver conflictos de manera visible. No confirmar cobro offline ni reutilizar sesión revocada sin validación.
- No cachear respuestas sensibles indiscriminadamente; separar datos por empresa/sucursal, purgar al salir/cambiar contexto y gestionar actualización del service worker.
- Conexiones WebSocket con reconexión y recuperación de estado; no depender de ejecución en background del teléfono.
- Dispositivos no deben acceder directamente a la base de datos.
- El funcionamiento con HTTPS en red local requiere resolver DNS y confianza de certificados, validar en dispositivos reales.

### 9.3 Infraestructura y operaciones

Servicios iniciales: reverse proxy, aplicación Rust, frontend estático, PostgreSQL con volumen persistente, worker si separado y agente de impresión local. Configuración via variables y secretos fuera de código. Healthchecks, políticas de reinicio, arranque reproducible, migrations controladas y versionadas, restauración y actualización documentadas.
- Segmentar red de impresoras/administración cuando sea viable; no publicar PostgreSQL ni servicios internos en Internet.
- Conexiones remotas mediante HTTPS, autenticación segura y conectividad administrativa restringida.
- Backups cifrados cuando corresponda y almacenados fuera del equipo principal, con retención y pruebas periódicas. Definir objetivos RPO/RTO con propietario.
- Una UPS reduce caída por corte eléctrico, no reemplaza backups ni redundancia.
- Hardware orientativo (no benchmark): mini PC x86-64 tipo Intel N100/N150 o equivalente, 8 GB RAM mínimo candidato, 16 GB preferible, SSD 256/512 GB, Linux LTS, router Wi-Fi y red estable. Probar carga real antes de comprar/desplegar.
- Caja puede ser ordenador/tablet; cocina pantalla/tablet; garzón teléfono existente; térmicas 80/58 mm de compatibilidad comprobada; terminal de pago independiente/integrada según decisión.

## 10. Seguridad, privacidad y auditoría

- Hash de contraseñas con Argon2id u opción robusta validada, parámetros ajustados; ninguna contraseña en claro.
- HTTPS, cookies seguras HttpOnly/SameSite o estrategia equivalente; CSRF si aplica, CORS restringido, sesiones revocables. MFA para administración privilegiada como recomendación.
- Control de fuerza bruta, recuperación de cuenta segura, desactivación y expiración de sesiones; no mostrar detalles internos.
- Validación en backend, consultas parametrizadas, limitación de tamaño de peticiones y archivos, sanitización de entradas y salida, protección frente a XSS, IDOR, SQLi y abuso.
- Autorización en cada operación, exportación, canal de eventos y agente de impresión; pruebas de fuga entre tenants a nivel HTTP, consultas y WebSocket.
- Separación desarrollo/pruebas/producción. Credenciales y secretos rotables, nunca registrar tokens ni datos de pago.
- Datos personales mínimos; retención, derechos, medidas de acceso y eliminación/anónimo según necesidades y normativa aplicable validada.
- Auditoría: actor, rol/contexto, empresa/sucursal, acción, objeto, timestamp, motivo, correlation_id, cambios relevantes sin secretos. Registrar intentos denegados significativos y cambios de privilegios.
- Operaciones a auditar: login/logout, cambio sucursal, altas/bajas y roles, cambios de precio/receta, confirmación/anulación de pedido, descuentos, cobros/refunds, apertura/cierre, movimientos/ajustes/mermas, reimpresión, estado fiscal, exportaciones sensibles y restauraciones.
- Proteger auditoría de edición por usuarios normales. Retención y acceso administrativo explícito. Logs técnicos y auditoría de negocio son distintos.
- Utilizar dependencias con licencia compatible con el modelo comercial; revisar inventario y avisos de licencia. No reutilizar código de terceros sin cumplir condiciones.

## 11. Requisitos no funcionales y calidad

| ID | Condición |
|---|---|
| RN-001 | Interfaz responsive, accesible y táctil; navegar con teclado cuando aplique |
| RN-002 | Frontend y backend separables, módulos con contratos claros |
| RN-003 | Transacciones consistentes, integridad referencial, concurrencia e idempotencia |
| RN-004 | Aislamiento de tenant y sucursal probado; autorización de servidor |
| RN-005 | Estado de conexión visible y recuperación sin duplicidad |
| RN-006 | HTTPS y seguridad de sesión/contexto en web, REST y WS |
| RN-007 | Logs correlacionados y auditoría consultable, sin secretos |
| RN-008 | Backup, restauración y actualizaciones reproducibles |
| RN-009 | Tests automatizados y CI con calidad antes de merge |
| RN-010 | Soporte base para Chrome/Edge/Safari y navegadores móviles acordados, probado en equipos reales |
| RN-011 | Uso eficiente de imágenes/datos en móviles, paginación y consultas indexadas |
| RN-012 | API documentada, errores estables y versionado |
| RN-013 | Configuración por ambiente, no hardcodear local, fecha, moneda ni credenciales |
| RN-014 | Internacionalización preparada; español Chile inicial |
| RN-015 | Datos sintéticos de desarrollo; sin datos de clientes reales en pruebas |
| RN-016 | Criterios de rendimiento y disponibilidad medidos antes de producción |
| RN-017 | Diseño original, componentes consistentes y sin dependencia obligatoria de tiendas |
| RN-018 | No depender de un proveedor de nube o integración sin mecanismo de reemplazo razonable |

Metas candidatas, no compromisos: respuesta de operaciones internas habituales bajo 500 ms p95 en entorno de prueba acordado; evento de cocina visible en 2 s para red saludable; probar concurrencia de al menos una configuración de 2 cajas, 5 garzones y 2 estaciones como hipótesis inicial. Acordar volumen de productos/pedidos, locales, usuarios concurrentes, SLA, RPO/RTO y dispositivos antes de fijar umbrales. Realizar mediciones realistas; no afirmar cumplimiento sin pruebas.

## 12. Navegación y experiencia por rol

- Login / selección empresa-sucursal / cambio sucursal accesible, mostrar siempre local activo.
- POS: catálogo, carrito, canal, descuentos autorizados, pagos, impresión y cierre.
- Garzón: mesas, pedidos, búsqueda, envío y estado, acciones rápidas.
- KDS: vista por estación, columnas/estados y tiempos, indicadores de conexión.
- Caja: apertura, cobros, movimientos, arqueo, historial.
- Administración: dashboard, catálogo, precios, recetas, almacenes, usuarios/roles, sucursales, configuración, reportes/auditoría.
- QR público: menú responsive, disponibilidad, sin datos internos.
- Estilos: interfaz propia, moderna y funcional; estados reconocibles mediante texto además de color, feedback de acción, no sobrecargar con elementos decorativos.
- Diseñar primero prototipos originales de los flujos críticos y validar con un operador/garzón/cajero.

## 13. Criterios de aceptación (mínimos comprobables)

Cada caso debe tener pruebas positivas y negativas, datos de ejemplo y evidencia. No se aceptan demos con botones sin lógica ni datos de producción ficticios presentados como reales.

| ID | Escenario | Resultado esperado |
|---|---|---|
| CA-001 | Dos empresas creadas con productos/pedidos similares | Ninguna accede a objetos, reportes ni eventos de la otra |
| CA-002 | Usuario asignado solo a S01 intenta operar S02 via API | Denegado aunque conozca IDs |
| CA-003 | Un usuario autorizado S01/S02 inicia S01 | Solo escribe en S01; S02 se muestra como autorizada |
| CA-004 | Cambio explícito S01 a S02 sin bloqueo | Se activa S02 y se audita el cambio |
| CA-005 | Dispositivo anterior intenta escribir tras cambio | Denegado por contexto revocado |
| CA-006 | Dos cambios concurrentes desde varios dispositivos | Solo un contexto autoritativo; no hay dos activos |
| CA-007 | Cambio de sucursal con caja propia abierta/cobro crítico | Bloqueado o exige traspaso autorizado; no pierde datos |
| CA-008 | Roles distintos de un mismo usuario por sucursal | Permisos correctos al cambiar, sin privilegios residuales |
| CA-009 | Administrador revoca asignación mientras sesión activa | Contexto y suscripción dejan de operar |
| CA-010 | Dos usuarios diferentes toman pedidos en misma sucursal | Ambos operan sin pérdida de datos |
| CA-011 | Usuario consulta consolidado autorizado | Lectura válida; no habilita escritura fuera de contexto |
| CA-012 | API/WS intenta acceder a otra sucursal/tenant | Denegación y registro apropiado; no filtrar datos |
| CA-013 | Dos cajas diferentes y turnos abiertos | Operación y totalización independientes |
| CA-014 | Producto con variante, combo y extra | Valida cantidades, precio y consumo en backend |
| CA-015 | Garzón crea pedido de mesa en teléfono | Confirmación y número visible, datos persistidos |
| CA-016 | Enviar mismo pedido dos veces con misma clave | Un solo pedido/tareas y respuesta consistente |
| CA-017 | Dos personas editan pedido con versión antigua | Conflicto visible, no sobrescritura silenciosa |
| CA-018 | Pedido combina hamburguesa, papas y bebida | Cada estación recibe solamente sus tareas |
| CA-019 | Agregar un producto a pedido confirmado | Solo las líneas nuevas se envían como adición |
| CA-020 | Cocina marca una tarea lista | Garzón ve actualización y pedido completo solo si todas están listas |
| CA-021 | Caída WS y reconexión | Recupera cambios perdidos sin duplicar pedidos |
| CA-022 | Impresora apagada/desconectada | Pedido persiste, trabajo fallido visible y reintento auditable |
| CA-023 | Precuenta con propina rechazada | Cobro no incluye propina no aceptada |
| CA-024 | Venta con efectivo + tarjeta + transferencia | Suma aplicada correcta, vuelto en efectivo si procede y desglose |
| CA-025 | Cobro repetido por timeout | No duplica el pago; estado incierto reconciliable |
| CA-026 | Devolución parcial autorizada | Registro compensatorio, saldo y auditoría coherentes |
| CA-027 | Cierre con ingresos, egresos y cobros | Efectivo esperado, contado y diferencia verificables |
| CA-028 | Intentar cobrar contra turno cerrado | Denegado |
| CA-029 | Receta con extra y unidad distinta | Conversión y consumo según receta/versiones |
| CA-030 | Repetir evento de consumo | Solo un movimiento efectivo |
| CA-031 | Cancelación antes/después de preparar | Liberación/reserva o merma según regla, sin restauración falsa |
| CA-032 | Cambio de precio/receta posterior a venta | Histórico conserva snapshot |
| CA-033 | Operaciones compiten por último stock | Política aplicada sin doble asignación silenciosa |
| CA-034 | Ventas por local y período | Reporte cuadra con transacciones/devoluciones y filtros |
| CA-035 | Carta QR local actualiza precio/disponibilidad (P1) | Menú refleja estado permitido, sin exponer datos privados |
| CA-036 | Delivery con costo de despacho (P1) | Costo, estados y cobro correctamente separados |
| CA-037 | Proveedor fiscal devuelve error/timeout | Estado no aceptado, reintento/reconciliación sin duplicidad |
| CA-038 | Usuario sin permiso modifica precio o anula | Backend deniega aunque manipule interfaz |
| CA-039 | Se cambia sucursal, se vuelve atrás en navegador | Cache anterior no permite operar ni expone datos indebidos |
| CA-040 | Internet cae en despliegue local con LAN intacta | Operaciones internas continúan; integraciones externas indican indisponibilidad |
| CA-041 | LAN/servidor cae durante envío | Borrador no confirmado, reintento seguro al restablecer |
| CA-042 | Restauración de backup en entorno aislado | Sistema abre y reconcilia datos, evidencia documentada |
| CA-043 | Pruebas Android/iOS/desktop | Flujos esenciales utilizables en navegadores acordados |
| CA-044 | Dos locales híbridos pierden conexión (P2) | Exclusividad de sucursal preservada bajo política aprobada |
| CA-045 | Reimpresión/cambio de rol/anulación | Auditoría registra quién, cuándo, local, razón y referencia |
| CA-046 | Sesión cambia local mientras modificación concurrente está en curso | Orden transaccional definido, operación antigua no se confirma luego de activación nueva |

### Ejemplo integral de prueba

1. Alta empresa E01, sucursales S01/S02 y empresa E02 independiente.
2. Crear usuarios garzón asignado a S01/S02, cajero S01, cocinero S01, supervisor S02.
3. Configurar dos estaciones, una caja, mesa, hamburguesa y bebida con precios/recetas.
4. Abrir caja, confirmar pedido móvil con modificador; comprobar stock según momento configurado.
5. Cocina recibe sus tareas y prepara; confirmar aviso al garzón.
6. Cobrar de forma mixta, imprimir precuenta/comprobante según flujo y auditar.
7. Cerrar caja y validar reportes; verificar que E02 no ve información.
8. Usuario cambia a S02; sesión S01 se rechaza; verifica rol de S02.
9. Repetir con dos dispositivos, pérdida de conexión e impresora apagada.

## 14. Plan de trabajo propuesto

1. **Diseño y contratos:** confirmar decisiones pendientes, mapa de dominios, modelo lógico, ADR, story map, prototipos, contratos API, amenazas y pruebas.
2. **Fundación P0:** repositorio, CI/CD, PostgreSQL/migraciones, autenticación, empresas, sucursales, roles, contexto exclusivo, auditoría, configuraciones; pruebas de aislamiento y concurrencia. No diferir multiempresa/sucursal.
3. **Operación P0:** catálogo, modificadores/combos, POS, garzón, mesas básicas, pedidos, KDS y eventos, impresión inicial.
4. **Finanzas e inventario P0:** multicaja, turnos, pagos mixtos, cancelaciones/devoluciones, recetas, stock, mermas básicas, reportes operativos, autorización fiscal antes de producción si corresponde.
5. **Estabilización:** pruebas E2E/dispositivos/periféricos reales, fallos, restauración, seguridad, carga, capacitación y piloto supervisado.
6. **P1:** compras/proveedores, gestión de clientes y delivery, carta QR, reportes avanzados/exportaciones, funcionalidades de mesas ampliadas, alertas y transferencias.
7. **P2:** SaaS de mayor escala, integraciones externas y autopedido, operación híbrida distribuida con garantías probadas, gestión administrativa adicional.

El orden de fases no es una estimación de plazos; acordar recursos y capacidad antes de comprometer fechas.

## 15. Entregables obligatorios del equipo de desarrollo

- Repositorio Git con README de instalación, .env.example sin secretos, estructura modular y estándares de código.
- Especificación de arquitectura y decisiones ADR (incluyendo contexto global de sucursal y modo de despliegue).
- Modelo entidad-relación y diccionario de datos, migraciones reproducibles, seed sintético.
- Contrato OpenAPI, ejemplos de requests/responses, códigos de error y contrato de eventos.
- PWA funcional y responsive con interfaces originales por rol; prototipos aprobados antes de consolidar diseño.
- Backend y frontend funcionales, contenedores y documentación de configuración.
- Matriz rol/permisos, escenarios de seguridad y auditoría.
- Pruebas automatizadas unitarias, integración con DB, E2E, concurrencia y autorización; evidencia de aceptación.
- Manual de operación, impresión, apertura/cierre, recuperación, backup/restore, actualización y soporte.
- Inventario de dependencias/licencias y tratamiento de secretos.
- Guía de despliegue, operación local/nube acordada, monitoreo, checklist preproducción y plan de rollback.
- Registro de requisitos pendientes y limitaciones; no ocultar funcionalidades simuladas o no implementadas.

## 16. Definition of Done

Un requisito se considera terminado solo cuando:

- Se implementa en backend y UI requerida, no solamente maqueta.
- Cumple reglas de tenant, sucursal activa, permiso y auditoría cuando corresponda.
- Incluye validaciones, estados de error, concurrencia/idempotencia aplicable.
- Migraciones, contrato API y documentación actualizados.
- Pruebas automatizadas y criterio de aceptación aprobados, sin regresiones críticas.
- Código revisado y versionado; CI exitosa.
- No contiene secretos ni datos sensibles indebidos.
- Puede desplegarse/reproducirse en entorno de pruebas.
- Las integraciones externas se comprueban con entorno/proveedor autorizado o se identifican expresamente como pendientes.
- Los defectos críticos que comprometan pedidos, caja, stock, seguridad o exclusividad de sucursal bloquean la salida a producción.

## 17. Decisiones que debe validar Luis Mariño

| ID | Decisión pendiente | Propuesta inicial |
|---|---|---|
| DP-01 | Nombre/identidad comercial | Definir antes del branding |
| DP-02 | Despliegue MVP | Local para piloto offline de un local, nube central si lanzamiento multisucursal remoto |
| DP-03 | Sesiones simultáneas dentro de una misma sucursal | Permitir varias; única sucursal activa por identidad |
| DP-04 | Identidad en varias empresas | Permitir membresías separadas si se requiere; contexto operativo único |
| DP-05 | Roles múltiples por asignación y aprobación especial | RBAC flexible, mínimo privilegio |
| DP-06 | Cambio sucursal con caja abierta | Bloquear hasta cierre/traspaso formal |
| DP-07 | Prepago/postpago y cuentas parciales | Ambos canales; definir cuándo cerrar |
| DP-08 | Momento de reserva/consumo de stock y stock negativo | Reserva al confirmar, consumo al preparar, bloqueo negativo salvo excepción |
| DP-09 | Método de costeo y definición margen | Promedio ponderado candidato |
| DP-10 | Propinas, descuentos, impuestos y redondeo | Parámetros validados para Chile |
| DP-11 | Proveedor fiscal y terminal de pago | Investigar y validar integración/contingencia antes de producción |
| DP-12 | Modelos de impresora y gaveta | 80 mm red preferible; verificar equipos reales |
| DP-13 | Alcance delivery y QR del lanzamiento | P1 salvo prioridad comercial |
| DP-14 | Usuarios/volumen objetivo, dispositivos, SLA, RPO/RTO | Definir y medir con piloto |
| DP-15 | Retención, protección de datos, auditoría y soporte SaaS | Política explícita con validación normativa |
| DP-16 | Licencias, propiedad intelectual y comercialización | Código propio, dependencias compatibles con negocio |
| DP-17 | Si habrá transferencias multicaja y caja compartida | Una sesión por caja inicialmente |
| DP-18 | Numeración, día comercial y cierres que cruzan medianoche | Zona local, regla de negocio explícita |
| DP-19 | Sincronización híbrida distribuida | P2, no habilitar hasta garantizar contexto único y reconciliación |
| DP-20 | Alcance de reportes consolidados y permisos gerenciales | Lectura separada de sucursal operativa |

## 18. Instrucciones al desarrollador

Leer el documento completo antes de elegir implementación. Elaborar propuesta de diseño y estimación, identificar dependencias y riesgos, confirmar decisiones pendientes con el propietario. No cambiar unilateralmente el requisito de exclusividad de sucursal, el alcance multiempresa ni la prioridad de seguridad. Si surge una restricción técnica que impida un requisito, documentar la alternativa y solicitar decisión; no simular ni omitir silenciosamente.

La prioridad de este proyecto es una operación comercial confiable, no acumular tecnologías. Mantener una arquitectura simple y modular, código mantenible, pruebas reproducibles y trazabilidad de cada decisión.
